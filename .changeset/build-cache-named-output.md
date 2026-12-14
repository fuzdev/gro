---
'@fuzdev/gro': patch
---

fix: `gro build`'s cache covers an output named `build.json`, which it skipped, so changing or deleting one no longer leaves the cache valid
