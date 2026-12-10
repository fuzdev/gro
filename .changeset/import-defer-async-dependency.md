---
'@fuzdev/gro': patch
---

fix: on gro, an `import.defer()` of a module whose async dependencies settle in a later turn resolves with the deferred namespace; it had aborted the process
