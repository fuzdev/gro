// each member `src/authority_map.json` says eval refuses, by its path, with what calling it
// the way that would observe what it reads throws: its class and message, or `returned`
const formatter = new Intl.DateTimeFormat('en-US', { timeZone: 'UTC' });
const shared = new Int32Array(new SharedArrayBuffer(4));
/** @type {Record<string, () => unknown>} */
const calls = {
	Date: () => Date(),
	'Date.now': () => Date.now(),
	'Date.prototype.constructor': () => new Date.prototype.constructor(),
	'Intl.DateTimeFormat.prototype.format': () => formatter.format(),
	'Intl.DateTimeFormat.prototype.formatToParts': () => formatter.formatToParts(),
	'Math.random': () => Math.random(),
	'Temporal.Now.instant': () => Temporal.Now.instant(),
	'Temporal.Now.plainDateISO': () => Temporal.Now.plainDateISO(),
	'Temporal.Now.plainDateTimeISO': () => Temporal.Now.plainDateTimeISO(),
	'Temporal.Now.plainTimeISO': () => Temporal.Now.plainTimeISO(),
	'Temporal.Now.timeZoneId': () => Temporal.Now.timeZoneId(),
	'Temporal.Now.zonedDateTimeISO': () => Temporal.Now.zonedDateTimeISO(),
	'Atomics.wait': () => Atomics.wait(shared, 0, 0, 1),
	'Atomics.waitAsync': () => Atomics.waitAsync(shared, 0, 0, 1),
	'%Crypto.prototype%.getRandomValues': () => crypto.getRandomValues(new Uint8Array(1)),
	'%Crypto.prototype%.randomUUID': () => crypto.randomUUID(),
	'%Performance.prototype%.now': () => performance.now(),
	'%Performance.prototype%.mark': () => performance.mark('refused'),
	'%Performance.prototype%.measure': () => performance.measure('refused'),
	'%Performance.prototype%.toJSON': () => performance.toJSON(),
	'%Performance.prototype%.timeOrigin': () => performance.timeOrigin,
	'AbortSignal.timeout': () => AbortSignal.timeout(1)
};
/** @type {Record<string, string>} */
const outcomes = {};
for (const [path, call] of Object.entries(calls)) {
	try {
		call();
		outcomes[path] = 'returned';
	} catch (error) {
		const { name, message } = /** @type {Error} */ (error);
		outcomes[path] = `${name}: ${message}`;
	}
}
export default outcomes;
