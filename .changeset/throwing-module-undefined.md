---
'@fuzdev/gro': patch
---

fix: a task, genfile, or other module whose import throws `undefined`, `null`, a symbol, or an object with no prototype is reported, as `Unknown error: undefined` for `undefined`, beside the others that failed, where reporting it threw a `TypeError`, which also ended `gro task`'s listing
