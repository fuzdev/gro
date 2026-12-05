---
'@fuzdev/gro': patch
---

fix: on gro, a failed fs `copy` or `rename` the OS reports gives its error a cause naming both ends, `<from> -> <to>: ` before the OS's words, as the Node module's cause names them, so a refusal at the destination, whose error names `from`, says where it was going; the error's path is unchanged
