---
'@fuzdev/gro': patch
---

fix: `gro commit` takes exactly one positional, the message, so with none or with an unquoted message of several words it fails its args validation instead of throwing a `TypeError` or committing only the first word
