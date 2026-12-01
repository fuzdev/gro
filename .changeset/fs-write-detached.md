---
'@fuzdev/gro': patch
---

fix: `write` on `@fuzdev/gro/fs.ts`'s directory handles refuses a view of a detached buffer with a `TypeError` before opening the file, where it emptied the file on Node 26 and failed with `FsError` `io_error` after emptying it on Node 24; a view is copied when `write` is called, so detaching or changing its buffer while the write runs no longer empties the file or changes what's written
