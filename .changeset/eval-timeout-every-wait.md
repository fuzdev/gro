---
'@fuzdev/gro': patch
---

fix: `gro eval --timeout` stops a run waiting with no JS running, as on a `WebAssembly.compileStreaming` whose source never settles under `--jit`, at the deadline as `timeout`, where it waited forever; the drain, a top-level `await`, and a driver's evaluation, call, and `after_drain` each race the deadline
