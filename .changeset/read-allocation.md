---
'@fuzdev/gro': patch
---

fix: on gro's runtime, a read whose buffer can't be allocated rejects with `io_error`, its cause Node's message, and a spawn result or chunk whose buffer can't be allocated throws `RangeError`, where both ended the process
