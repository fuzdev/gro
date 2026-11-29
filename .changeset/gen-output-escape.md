---
'@fuzdev/gro': patch
---

fix: `gro gen` names a refused output by its path relative to the project, as it names the genfile, and escapes the control characters in it and in the real path it resolves to
