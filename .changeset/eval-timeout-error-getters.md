---
'@fuzdev/gro': patch
---

fix: `gro eval --timeout` stops JS that starts after the stop, like an uncaught error's getters its report reads, where a getter read after the stop ran unbounded
