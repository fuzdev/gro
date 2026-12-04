---
'@fuzdev/gro': patch
---

fix: `spawn`'s output bytes are typed `Uint8Array<ArrayBuffer>`, the plain copies they are, where they were `Uint8Array`: a byte-captured call's `stdout` and `stderr`, and the chunks of a started child's `stdout` and `stderr`, so they pass where a `BufferSource` is wanted; a fake child's streams yield `Uint8Array<ArrayBuffer>` too
