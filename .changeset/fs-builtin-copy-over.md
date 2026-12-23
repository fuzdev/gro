---
'@fuzdev/gro': patch
---

fix: on gro, `FsDir.copy` over a file empties it before giving it any permission bit of its source's that it lacked, as on Node
