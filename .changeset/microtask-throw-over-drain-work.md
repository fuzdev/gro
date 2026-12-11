---
'@fuzdev/gro': patch
---

fix: on gro, a `queueMicrotask` callback's throw is the run's error, as on Node: an `import()` started in its drain no longer runs its handlers or evaluates its module, and the throw is no longer reported as `Uncaught (in promise) null`; a rejection no one handled from that drain, a timer due by the next turn, or a task's handler no longer runs before it or replaces it, and the first uncaught error dispatched stays the one reported
