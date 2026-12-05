// A blob's stream as a run's first use of `Blob`, which loads the file script and then the streams'
// script inside its call, swept up from the stack's limit (`sweep.js`).
import { sweep } from './sweep.js';

export default sweep(() => typeof new Blob(['x']).stream().getReader);
