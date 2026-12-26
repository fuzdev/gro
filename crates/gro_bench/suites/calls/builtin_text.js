// A string past ASCII handed to a builtin module that needs no grant, which encodes it as UTF-8.
// The module hashes it, a key's context, which is more of the row than the encoding.
import { create_derive_key_hasher } from '@fuzdev/gro/blake3.ts';

const text = 'gr\u00f6\u20ac'.repeat(4096);
let sum = 0;
for (let i = 0; i < 5000; i++) sum += create_derive_key_hasher(text).finalize().length;
console.log(sum);
