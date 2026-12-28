// The console's first print of what can hide a credential, a `URL`'s, by the hook the console calls,
// swept up from the stack's limit (`sweep.js`).
import { sweep } from './sweep.js';

const url = /** @type {any} */ (new URL('https://a:b@x.test/'));
const HOOK = Symbol.for('Deno.privateCustomInspect');
export default sweep(() => url[HOOK]((/** @type {any} */ printed) => typeof printed.href, {}));
