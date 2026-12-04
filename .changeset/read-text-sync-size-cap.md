---
'@fuzdev/gro': patch
---

fix: on the Node gro, `fs`'s `read_text_sync` refuses a file past `2 ** 31 - 1` bytes with `io_error` before reading it, as `read_text` and gro do, where it read the file into memory until Node refused the string or the process ran out of memory
