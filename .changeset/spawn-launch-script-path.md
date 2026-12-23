---
'@fuzdev/gro': patch
---

fix: on Node, a `launch_failed` from a `#!` script run through a symlink names the path it was run at in its cause, as on gro, where it named the file the symlink leads to
