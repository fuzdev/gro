---
'@fuzdev/gro': patch
---

fix: on Node, a `launch_failed` from a call whose `cwd` is gone or no longer a directory says so in its cause, `its working directory /p/gone can't be opened`, as on gro, where it read as the program missing
