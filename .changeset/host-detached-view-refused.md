---
'@fuzdev/gro': patch
---

fix: on gro, fs `write` and spawn `out` and `out_bytes` refuse data in a view of a detached buffer with a `TypeError`, `fs can't write a view of a detached buffer` and `stdin can't write a view of a detached buffer`, before the target is opened or the program launches, where the write emptied the file and the program was sent nothing
