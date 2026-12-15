---
'@fuzdev/gro': patch
---

fix: on gro's runtime, a read whose buffer can't be allocated rejects with `io_error`, its cause Node's message, and a spawn result whose buffer can't be allocated rejects with `RangeError`, as does a started child's chunk, its stream then ending as when its reader leaves early, where both ended the process
