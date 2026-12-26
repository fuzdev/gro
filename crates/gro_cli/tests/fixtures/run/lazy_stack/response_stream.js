// A response's `body` as a run's first use of a stream, which loads the streams' script inside its
// getter, swept up from the stack's limit (`sweep.js`).
import { sweep } from './sweep.js';

void Response;
export default sweep(() => typeof new Response('a').body?.getReader);
