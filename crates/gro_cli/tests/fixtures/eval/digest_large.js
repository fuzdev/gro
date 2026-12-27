// a digest of more than half of the process's memory cap, which has no room for a copy of it
export default new Uint8Array(
	await crypto.subtle.digest('SHA-256', new ArrayBuffer(1.25 * 2 ** 30))
).length;
