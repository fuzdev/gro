---
'@fuzdev/gro': patch
---

fix: `read` and `read_if_exists` on `@fuzdev/gro/fs.ts`'s directory handles return bytes spanning an `ArrayBuffer` of their own, copying when Node 24 reads bytes that don't fill their buffer: a file reporting size 0 (`/proc/self/status`, a FIFO, an empty file) or holding less than its reported size (a sysfs file), so a read's `buffer` no longer holds other bytes of the process
