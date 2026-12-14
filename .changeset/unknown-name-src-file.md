---
'@fuzdev/gro': patch
---

fix: an unknown task name is always reported as one, where it gave a stack when `src` or `src/lib` is a file or the hinted path can't be read, and on gro, in a project that installs no Gro, named a missing peer of Gro's
