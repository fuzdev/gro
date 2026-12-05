// The streams' first use swept up from the stack's limit (`sweep.js`).
import { sweep } from './sweep.js';

export default sweep(() => typeof ReadableStream);
