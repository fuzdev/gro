---
'@fuzdev/gro': patch
---

fix: `WebAssembly.compileStreaming` and `WebAssembly.instantiateStreaming` on the binary, in `gro run`, a command of Gro's, and `gro eval --jit`, reject with a `TypeError` naming the fix (compile the module's bytes with `WebAssembly.compile` or `WebAssembly.instantiate`), since there is no `Response` global, where the process aborted (exit 134); a source that rejects rejects them with its own reason
