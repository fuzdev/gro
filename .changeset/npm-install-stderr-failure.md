---
'@fuzdev/gro': patch
---

fix: an install whose stderr can't be written to the terminal stops npm before it fails, where npm kept writing `node_modules`
