// A lazily loaded global's first use started in each frame from near the stack's limit up, a
// frame apart, so the first that has the stack its script's load needs loads it: nearer the limit
// the use throws the engine's own `RangeError`, before anything loads, and a use that loaded the
// script cut short would leave it half run, which the test sees as the script compiled again at
// the next use. Each entry runs one group's first use, and prints and exports how many uses threw
// the engine's `RangeError`, how many worked, any other failure, and what a use after the sweep
// gets.

/**
 * How many frames above the deepest one the stack allows start no use: one there could overflow in
 * the call that records it.
 */
const SKIPPED = 100;

/** How many uses are started, a frame apart, above the skipped frames. */
const HIGHEST = 4000;

/**
 * Sweeps `use` up from the stack's limit, then uses it once more.
 * @param {() => string} use what a first use of the group does, returning the type of what it got
 */
export const sweep = (use) => {
	let engine = 0;
	let worked = 0;
	/** @type {Array<string>} */
	const other = [];
	let from_the_limit = 0;
	const dive = () => {
		try {
			dive();
		} catch (error) {
			if (from_the_limit++ >= SKIPPED && engine + worked + other.length < HIGHEST) {
				try {
					use();
					worked++;
				} catch (failure) {
					if (
						failure instanceof RangeError &&
						failure.message === 'Maximum call stack size exceeded'
					) {
						engine++;
					} else {
						const read = String(failure);
						if (!other.includes(read)) other.push(read);
					}
				}
			}
			throw error;
		}
	};
	try {
		dive();
	} catch {
		// the overflow that found the limit
	}
	const result = { engine, worked, other, later: use() };
	console.log(JSON.stringify(result));
	return result;
};
