// The compression streams' first use, whose script loads the streams' as it loads, swept up from
// the stack's limit (`sweep.js`).
import { sweep } from './sweep.js';

export default sweep(() => typeof CompressionStream);
