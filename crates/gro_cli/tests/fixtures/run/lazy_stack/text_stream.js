// A text encoder stream, which reads the streams' `TransformStream` as a global, swept up from the
// stack's limit (`sweep.js`).
import { sweep } from './sweep.js';

export default sweep(() => typeof new TextEncoderStream().readable);
