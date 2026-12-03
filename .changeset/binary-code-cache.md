---
'@fuzdev/gro': patch
---

perf: gro carries V8's code cache of Gro's own embedded modules, every function compiled when the binary is built from its own startup snapshot, so a command of Gro's and a `gro run` that imports `@fuzdev/gro` load those modules without parsing or compiling them; the binary grows by the cache, and no file, variable, or flag reads or writes one at a run
