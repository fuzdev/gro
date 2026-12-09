---
'@fuzdev/gro': patch
---

fix: on gro, a first `import()` of a builtin runs none of its caller's queued jobs inside the call, as Node orders it; a `.then` queued just before the call in a timer had run when the call returned
