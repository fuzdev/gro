---
'@fuzdev/gro': patch
---

fix: `read` and `read_if_exists` on `@fuzdev/gro/fs.ts`'s directory handles are typed `Promise<Uint8Array<ArrayBuffer>>` and `Promise<Uint8Array<ArrayBuffer> | null>`, as both the Node module and gro's builtin return a view of a plain `ArrayBuffer`, so the bytes pass to APIs taking a `BufferSource`, like Node's `crypto.subtle.digest`, without a cast
