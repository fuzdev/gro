// A transfer through `structuredClone`, which loads the streams' script, swept up from the stack's
// limit (`sweep.js`).
import { sweep } from './sweep.js';

export default sweep(() => {
	const buffer = new ArrayBuffer(1);
	return typeof structuredClone(buffer, { transfer: [buffer] });
});
